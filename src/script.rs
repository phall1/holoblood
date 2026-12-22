use crate::model::{Entity, World};
use anyhow::{Context, Result, anyhow, ensure};
use psychoscript::{HostError, HostFunction, HostValue, Limits, Runtime};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json, to_value};
use std::sync::{Arc, Mutex};

pub const GUIDE: &str = r##"PsychoScript (JavaScript syntax, no file, network or process access)
Use top-level return for a JSON result. Changes are staged together. Reads
return copies; use put or patch to persist edits.

world.put(id, entity)      create or replace an entity
world.globe(id, fields)    put with kind "globe"
world.graph(id, fields)    put one graph node (kind "node", links: [otherId,...])
world.chart(id, spec)      sparkline, bars or vectors; see holo describe charts
world.measure(a, b)        distance and great-circle metrics between entity IDs
world.patch(id, fields)    replace specified fields on an existing entity (shallow)
world.remove(id)           remove entity, inbound links and its selection
world.get(id)              entity or null
world.entities()           object keyed by id
world.query(filterObject)  CLI filters, e.g. {kind:"node"}; returns {count, ids, entities}
world.path(request)        evidence paths and neighborhoods; see holo describe path
world.nearby(request)      one or more spherical searches; see holo describe nearby
world.terrain(tile)         import a height grid; see holo describe terrain
world.volume(request)      derive voxel mesh and provenance; see holo describe volume
world.style(request)       set preset or patch palette; see holo describe style
world.project(request)     map evidence onto analytical axes; see holo describe project
world.case(request)        cite, review and report evidence; see holo describe case
world.inspect()            staged world including density metadata
world.cell(lon,lat)        exact aggregate count and bounds, degrees
world.select(id)           select by id; pass null to clear
world.camera(fields)       update yaw, pitch (radians), distance, target [x,y,z]
world.timeline(fields)     update time (seconds), speed, or both
world.view(name)           "atlas", "graph" or "field"

Entity fields: kind, label, position [x,y,z], color "#rrggbb", size, links,
source, confidence, observed_at, status, hidden, data (custom JSON).
Kinds: globe, node, ring, particles, surface, path, mesh, panel, track, grid.
Paths and triangle meshes use data.points [[x,y,z],...]; tracks use
data.samples [[time,x,y,z],...].

world.globe("earth", {size: 1});
world.graph("station", {position: [1.2,0,0], links: ["earth"]});
world.select("station");
return world.get("station");
"##;

const MIB: usize = 1024 * 1024;

pub fn execute(world: &World, code: &str) -> Result<(World, Value)> {
    let state = Arc::new(Mutex::new(Transaction {
        world: world.clone(),
        remaining: 16 * MIB,
    }));
    let bindings = api(&state);
    let outcome = Runtime::make()
        .globals(move |_| [("world", bindings.clone())])
        .limits(Limits {
            timeout_ms: Some(3000),
            max_steps: Some(2_000_000),
            max_source_bytes: Some(256 * 1024),
            max_heap_bytes: Some((64 * MIB) as u64),
            max_objects: Some(250_000),
            max_strings: Some(250_000),
            max_array_length: Some(500_000),
            max_value_depth: Some(48),
            max_output_bytes: Some(64 * 1024),
            max_result_bytes: Some(4 * MIB),
            ..Limits::default()
        })
        .execute(code);
    let result = outcome.json().map_err(|d| {
        let location = d
            .location
            .map(|(line, col)| format!(" at {line}:{col}"))
            .unwrap_or_default();
        anyhow!("PsychoScript {}{location}: {}", d.kind, d.message)
    })?;
    let mut tx = state
        .lock()
        .map_err(|_| anyhow!("world transaction interrupted"))?;
    Ok((std::mem::take(&mut tx.world), result))
}

// VM heap accounting excludes the staged Rust world. Limit cumulative writes
// even when the script reuses the same object for every entity.
struct Transaction {
    world: World,
    remaining: usize,
}

type Method = fn(&mut World, &[Value]) -> Result<Value>;

impl Transaction {
    fn call(&mut self, method: Method, arity: usize, args: Vec<HostValue>) -> Result<HostValue> {
        ensure!(
            args.len() == arity,
            "expected {arity} arguments, got {}",
            args.len()
        );
        let args = args
            .iter()
            .map(|v| v.to_json().context("expected a JSON argument"))
            .collect::<Result<Vec<_>>>()?;
        let cost = 128 + serde_json::to_vec(&args)?.len();
        self.remaining = self
            .remaining
            .checked_sub(cost)
            .context("world argument budget exceeded (16 MiB)")?;
        Ok(HostValue::from_json(&method(&mut self.world, &args)?))
    }
}

fn api(state: &Arc<Mutex<Transaction>>) -> HostValue {
    let bind = |name: &'static str, arity, method: Method| {
        let state = Arc::clone(state);
        let function = HostFunction::new(move |args, _| {
            state
                .lock()
                .map_err(|_| anyhow!("world transaction interrupted"))
                .and_then(|mut tx| tx.call(method, arity, args))
                .map_err(|err| HostError::located("TypeError", format!("world.{name}: {err:#}")))
        });
        (name, HostValue::from(function))
    };
    HostValue::object([
        bind("get", 1, |w, a| Ok(to_value(w.entities.get(id(a)?))?)),
        bind("put", 2, |w, a| put(w, a, None)),
        bind("globe", 2, |w, a| put(w, a, Some("globe"))),
        bind("graph", 2, |w, a| put(w, a, Some("node"))),
        bind("chart", 2, chart),
        bind("measure", 2, measure),
        bind("patch", 2, patch),
        bind("remove", 1, remove),
        bind("entities", 0, |w, _| Ok(to_value(&w.entities)?)),
        bind("inspect", 0, |w, _| Ok(crate::api::describe_world(w))),
        bind("cell", 2, cell),
        bind("query", 1, |w, a| crate::analysis::query(w, &a[0])),
        bind("path", 1, |w, a| crate::traversal::query(w, a[0].clone())),
        bind("nearby", 1, |w, a| crate::spatial::query(w, a[0].clone())),
        bind("terrain", 1, |w, a| crate::terrain::apply(w, a[0].clone())),
        bind("volume", 1, |w, a| crate::volume::apply(w, a[0].clone())),
        bind("style", 1, |w, a| crate::style::apply(w, a[0].clone())),
        bind("project", 1, |w, a| {
            crate::projection::apply(w, a[0].clone())
        }),
        bind("case", 1, |w, a| crate::case::apply(w, a[0].clone())),
        bind("select", 1, |w, a| {
            w.selected = serde_json::from_value(a[0].clone())?;
            Ok(to_value(&w.selected)?)
        }),
        bind("camera", 1, |w, a| {
            w.camera = merge(&w.camera, &a[0])?;
            Ok(to_value(&w.camera)?)
        }),
        bind("timeline", 1, timeline),
        bind("view", 1, |w, a| {
            w.view = a[0].as_str().context("expected a view name")?.into();
            Ok(a[0].clone())
        }),
    ])
}

fn chart(world: &mut World, args: &[Value]) -> Result<Value> {
    crate::charts::chart(world, id(args)?, &args[1])
}

fn measure(world: &mut World, args: &[Value]) -> Result<Value> {
    crate::instruments::measure(world, id(args)?, id(&args[1..])?)
}

fn cell(w: &mut World, a: &[Value]) -> Result<Value> {
    crate::density::cell(
        w,
        a[0].as_f64().context("expected longitude")?,
        a[1].as_f64().context("expected latitude")?,
    )
}

fn id(args: &[Value]) -> Result<&str> {
    args[0]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("expected a nonempty string id")
}

fn put(world: &mut World, args: &[Value], kind: Option<&str>) -> Result<Value> {
    let id = id(args)?;
    ensure!(args[1].is_object(), "expected entity fields for {id:?}");
    let mut fields = args[1].clone();
    if let Some(kind) = kind {
        fields["kind"] = kind.into();
    }
    let entity: Entity =
        serde_json::from_value(fields).with_context(|| format!("invalid entity {id:?}"))?;
    let result = to_value(&entity)?;
    world.entities.insert(id.into(), entity);
    Ok(result)
}

fn merge<T: Serialize + DeserializeOwned>(current: &T, fields: &Value) -> Result<T> {
    let mut value = to_value(current)?;
    for (key, field) in fields.as_object().context("expected an object of fields")? {
        value[key] = field.clone();
    }
    Ok(serde_json::from_value(value)?)
}

fn patch(world: &mut World, args: &[Value]) -> Result<Value> {
    let id = id(args)?;
    let entity = world
        .entities
        .get_mut(id)
        .with_context(|| format!("no entity {id:?}"))?;
    *entity = merge(entity, &args[1]).with_context(|| format!("invalid patch for {id:?}"))?;
    Ok(to_value(entity)?)
}

fn remove(world: &mut World, args: &[Value]) -> Result<Value> {
    let id = id(args)?;
    if world.entities.remove(id).is_none() {
        return Ok(false.into());
    }
    if world.selected.as_deref() == Some(id) {
        world.selected = None;
    }
    for entity in world.entities.values_mut() {
        let previous = entity.links.len();
        entity.links.retain(|link| link != id);
        if previous != entity.links.len()
            && let Some(edges) = entity.data.get_mut("edges").and_then(Value::as_array_mut)
        {
            edges.retain(|edge| edge["to"] != id);
        }
    }
    Ok(true.into())
}

fn timeline(world: &mut World, args: &[Value]) -> Result<Value> {
    #[derive(Serialize, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Timeline {
        time: f64,
        speed: f64,
    }
    let next = merge(
        &Timeline {
            time: world.time,
            speed: world.speed,
        },
        &args[0],
    )?;
    world.time = next.time;
    world.speed = next.speed;
    Ok(json!({"time": next.time, "speed": next.speed}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analysis_bindings_share_staged_data() -> Result<()> {
        let (_, result) = execute(
            &World::default(),
            r#"
            world.graph("a",{position:[0,0,1],links:["b"],data:{geo:true,edges:[{to:"b",source:"provider"}]}});
            world.graph("b",{position:[1,0,0]});
            let path=world.path({from:"a",to:"b"});
            let nearest=world.nearby({lon:0,lat:0});
            world.remove("b");
            let count=world.volume({id:"bins",cell:0.1}).samples;
            return [path.path.hops, nearest.hits[0].id, world.path({from:"a"}).neighbors.length,count];
        "#,
        )?;
        assert_eq!(result, json!([1, "a", 0, 1]));
        Ok(())
    }

    #[test]
    fn staged_edits_and_json_result() {
        let (world, result) = execute(
            &World::default(),
            r#"
            world.globe("a", {size: 2});
            for (let i = 0; i < 3; i++) {
                world.graph("n" + i, {links: ["a"], position: [i, 0, 0]});
            }
            world.patch("n1", {label: "updated"});
            world.get("n1").label = "detached";
            world.select("a");
            world.camera({yaw: 1});
            world.timeline({time: 8, speed: 2});
            world.timeline({time: 9});
            world.view("graph");
            return [world.inspect().selected, world.entities().n1.label, world.get("missing"),
                    world.query({linked_to: "a"}).ids];
        "#,
        )
        .unwrap();
        assert_eq!(result, json!(["a", "updated", null, ["n0", "n1", "n2"]]));
        assert_eq!(world.entities["a"].kind, "globe");
        assert_eq!(world.entities["n1"].kind, "node");
        assert_eq!((world.camera.yaw, world.camera.distance), (1., 4.));
        assert_eq!((world.time, world.speed), (9., 2.));
        assert_eq!(world.view, "graph");
        let (next, _) = execute(&world, "world.remove('a');").unwrap();
        assert!(next.selected.is_none());
        assert!(next.entities["n2"].links.is_empty());
        assert_eq!(world.entities.len(), 4);
    }

    #[test]
    fn failed_calls_are_located_and_isolated() {
        let world = World::default();
        let err = execute(
            &world,
            "world.put('a', {kind:'node'});\nworld.patch('a', {siz: 2});",
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("world.patch") && err.contains("siz"), "{err}");
        assert!(world.entities.is_empty());
        assert!(execute(&world, "world.timeline({revision: 1});").is_err());
        assert!(execute(&world, "world.patch('absent', {});").is_err());
    }

    #[test]
    fn caught_errors_preserve_staged_fields_and_revision() {
        let original = World {
            revision: u64::MAX,
            ..World::default()
        };
        let (world, result) = execute(
            &original,
            r#"
            world.put("n", {kind: "node", label: "original"});
            try { world.patch("n", {label: "partial", position: [1]}); }
            catch (e) { return world.get("n").label; }
        "#,
        )
        .unwrap();
        assert_eq!(result, "original");
        assert_eq!(world.revision, original.revision);
    }

    #[test]
    fn confined_and_bounded() {
        for code in [
            "fetch('https://example.invalid')",
            "require('fs')",
            "while (true) {}",
            "return new Array(500001);",
            "return 'x'.repeat(4 * 1024 * 1024);",
        ] {
            assert!(execute(&World::default(), code).is_err(), "{code}");
        }
    }
}
