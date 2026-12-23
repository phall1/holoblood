//! Host-independent, incremental numeric programs. The host supplies time
//! and named inputs. Branch by cloning an Engine; computed buffers stay shared.
mod edit;
mod math;
mod plan;
mod strict;
pub use strict::parse_unique;
use plan::{Key, Plan};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub type Inputs = BTreeMap<String, f64>;

/// A buffer recomputed in place. `epoch` is the sample that last filled it.
#[derive(Clone)]
struct Slot {
    data: Vec<f64>,
    epoch: u64,
}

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
    cache: BTreeMap<Key, Slot>,
    epoch: u64,
    sampled: bool,
    state: Inputs,
    revision: u64,
    evaluated: BTreeSet<Key>,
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
        self.evaluated.len()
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
        let recomputed: Vec<_> = c
            .plan
            .order
            .iter()
            .filter(|id| self.evaluated.contains(&c.plan.keys[*id]))
            .collect();
        Ok(
            json!({"revision":self.revision,"definitions":keys,"inputs":c.plan.inputs,"clock":c.plan.clock,
                  "state":self.state,"outputs":c.program.outputs,"evaluated":self.evaluated(),
                  "order":c.plan.order,"recomputed":recomputed}),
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
        let program = strict::program(source)?;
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
            self.evaluated.clear();
            self.sampled = false;
        }
        Ok(Receipt {
            revision: self.revision,
            reused,
            changed,
            removed,
        })
    }
    /// Preview without advancing state.
    pub fn frame(&mut self, time: f64, inputs: &Inputs) -> Result<(), String> {
        self.run(time, inputs, false)
    }
    /// Sample, then commit all next values simultaneously.
    pub fn step(&mut self, time: f64, inputs: &Inputs) -> Result<(), String> {
        self.run(time, inputs, true)
    }
    /// The last sample's values for one output, borrowed. `None` after a failed sample.
    pub fn output(&self, name: &str) -> Option<&[f64]> {
        let c = self.live.as_ref().filter(|_| self.sampled)?;
        let id = c.program.outputs.get(name)?;
        Some(&self.cache[&c.plan.keys[id]].data)
    }
    pub fn output_names(&self) -> Vec<String> {
        let live = self.live.iter();
        live.flat_map(|c| c.program.outputs.keys().cloned()).collect()
    }
    pub fn input_names(&self) -> Vec<String> {
        let live = self.live.iter();
        live.flat_map(|c| c.plan.inputs.iter().cloned()).collect()
    }
    fn run(&mut self, time: f64, inputs: &Inputs, advance: bool) -> Result<(), String> {
        let c = self.live.clone().ok_or("no program loaded")?;
        if !time.is_finite() || inputs.values().any(|v| !v.is_finite()) {
            return Err("time and inputs must be finite".into());
        }
        if c.plan.inputs.iter().ne(inputs.keys()) {
            return Err(format!("expected inputs {:?}", c.plan.inputs));
        }
        self.sampled = false;
        self.epoch += 1;
        let mut dirty = BTreeSet::new();
        for id in &c.plan.order {
            let n = &c.program.nodes[id];
            let value = match n.op.as_str() {
                "input" => Some(inputs[n.name.as_ref().unwrap()]),
                "time" => Some(time),
                "state" => Some(self.state[n.name.as_ref().unwrap()]),
                _ => n.value,
            };
            if self
                .compute(&c, id, value)
                .map_err(|e| format!("{id}: {e}"))?
            {
                dirty.insert(c.plan.keys[id]);
            }
        }
        if advance {
            let next = c.program.next.iter();
            self.state = next
                .map(|(slot, id)| (slot.clone(), self.cache[&c.plan.keys[id]].data[0]))
                .collect();
        }
        self.evaluated = dirty;
        self.sampled = true;
        Ok(())
    }

    /// Refill one buffer if its own scalar changed or a dependency is newer.
    fn compute(&mut self, c: &Compiled, id: &str, scalar: Option<f64>) -> Result<bool, String> {
        let key = c.plan.keys[id];
        let node = &c.program.nodes[id];
        let deps: Vec<_> = node.args.iter().map(|arg| c.plan.keys[arg]).collect();
        if let Some(slot) = self.cache.get(&key)
            && scalar.is_none_or(|x| x.to_bits() == slot.data[0].to_bits())
            && deps.iter().all(|d| self.cache[d].epoch <= slot.epoch)
        {
            return Ok(false);
        }
        let mut data = self.cache.remove(&key).map_or(Vec::new(), |s| s.data);
        if let Some(values) = &node.values {
            data.clone_from(values);
        } else if let Some(value) = scalar {
            data = vec![value];
        } else {
            let args: Vec<_> = deps.iter().map(|d| self.cache[d].data.as_slice()).collect();
            math::evaluate(&node.op, &args, c.program.size, &mut data)?;
        }
        let epoch = self.epoch;
        self.cache.insert(key, Slot { data, epoch });
        Ok(true)
    }
}

pub fn guide() -> Value {
    let ops: BTreeMap<_, _> = math::OPS.iter().map(|op| (*op, math::arity(op))).collect();
    json!({"format":".holo","version":1,"operators_by_arity":ops,
      "nodes":"const(value), data(values of length size), time (seconds), input(name), state(name,value), or op with args referencing node IDs. u is inclusive 0..1, index starts at zero. Scalars broadcast.",
      "cli":"holo eval FILE --inputs '{}' --inspect; --png FILE for x/y/z, --wav FILE for audio. holo live takes one JSON request per line.",
      "live":["load: revision + program","inspect: definition addresses, execution order, recomputed IDs, state and inputs","patch: edit {expect:{id:address or null},nodes:{id:replacement or null}}","sample: time, inputs, advance (default false)","export: program","checkpoint: current state as initializers"],
      "feedback":"next maps every state slot name to a scalar node ID. frame previews; step advances simultaneously after sampling.",
      "limits":{"bytes":1048576,"nodes":512,"outputs":32,"size":1048576,"vector_elements":8388608},
      "example":{"version":1,"size":64,"nodes":{"a":{"op":"u"},"w":{"op":"sin","args":["a"]}},"outputs":{"signal":"w"}}})
}
